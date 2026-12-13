//! Cargo storage and the rules for transferring, discarding, and salvaging items.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::catalog::item_catalog::{ItemCatalog, ItemId};

/// A quantity of one catalog item, stored by its stable ID.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemStack {
    pub item: ItemId,
    pub quantity: u32,
}

impl ItemStack {
    pub fn total_weight(&self, items: &ItemCatalog) -> u64 {
        items
            .definition(self.item.as_str())
            .weight_for(self.quantity)
    }
}

/// Holds usable cargo, hidden salvage, and credits. Capacity applies only to usable cargo.
#[derive(Component, Debug)]
pub struct Inventory {
    pub capacity: u32,             // Max weight that fits in cargo
    stacks: Vec<ItemStack>,        // Real inventory that can be used
    hidden_stacks: Vec<ItemStack>, // Hidden inventory, used for guaranteed drops and other systems

    pub credits: u32, // Game currency: credits are purely digital so do not drop as loot directly
}

impl Default for Inventory {
    fn default() -> Self {
        // Loose cargo (such as debris) has no ship hold limiting its capacity.
        Self::with_capacity(u32::MAX)
    }
}

/// Marks an entity as a debris pile that the player can search.
#[derive(Component)]
pub struct Debris;

/// Graveyard wrecks must be searched before their cargo can be picked up.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WreckSearchState {
    Unsearched,
    Searching,
    Searched,
}

/// Explains why a selection could not be transferred or discarded.
#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    InsufficientStock {
        item: ItemId,
        requested: u32,
        available: u32,
    },
    CapacityExceeded {
        projected_weight: u64,
        capacity: u32,
    },
    QuantityOverflow {
        item: ItemId,
    },
}

impl Inventory {
    /// Creates an empty inventory with the given weight limit.
    pub fn with_capacity(capacity: u32) -> Self {
        Self {
            capacity,
            stacks: Vec::new(),
            hidden_stacks: Vec::new(),
            credits: 0, // Init with 0 credits
        }
    }

    /// Real cargo, excluding items reserved for guaranteed drops.
    pub fn stacks(&self) -> &[ItemStack] {
        &self.stacks
    }

    /// Returns the total weight of usable cargo.
    pub fn used_weight(&self, items: &ItemCatalog) -> u64 {
        self.stacks()
            .iter()
            .map(|stack| stack.total_weight(items))
            .fold(0, u64::saturating_add)
    }

    /// Returns the total catalog weight of the selected quantities.
    pub fn selection_weight(selected: &HashMap<ItemId, u32>, items: &ItemCatalog) -> u64 {
        selected
            .iter()
            .filter(|&(_, &quantity)| quantity != 0)
            .map(|(item, &quantity)| items.definition(item.as_str()).weight_for(quantity))
            .fold(0, u64::saturating_add)
    }

    /// Move the entire selection or leave both inventories untouched.
    /// Returns the number of real cargo units moved.
    pub fn transfer_to(
        &mut self,
        destination: &mut Self,
        selected: &HashMap<ItemId, u32>,
        items: &ItemCatalog,
    ) -> Result<u64, TransferError> {
        let units = self.selected_units(selected)?;
        if units == 0 {
            return Ok(0);
        }
        let projected_weight = destination
            .used_weight(items)
            .saturating_add(Self::selection_weight(selected, items));
        if projected_weight > u64::from(destination.capacity) {
            return Err(TransferError::CapacityExceeded {
                projected_weight,
                capacity: destination.capacity,
            });
        }

        for (item, &quantity) in selected {
            if destination
                .quantity(item.as_str())
                .checked_add(quantity)
                .is_none()
            {
                return Err(TransferError::QuantityOverflow { item: item.clone() });
            }
        }
        for stack in &self.stacks {
            let quantity = selected.get(&stack.item).copied().unwrap_or(0);
            destination.add(stack.item.as_str(), quantity);
        }
        self.subtract_selection(selected);
        Ok(units)
    }

    /// Discard the entire selection from real cargo, or leave it untouched if stock changed.
    pub fn discard(&mut self, selected: &HashMap<ItemId, u32>) -> Result<(), TransferError> {
        self.selected_units(selected)?;
        self.subtract_selection(selected);
        Ok(())
    }

    fn selected_units(&self, selected: &HashMap<ItemId, u32>) -> Result<u64, TransferError> {
        let mut units = 0;
        for (item, &requested) in selected {
            let available = self.quantity(item.as_str());
            if requested > available {
                return Err(TransferError::InsufficientStock {
                    item: item.clone(),
                    requested,
                    available,
                });
            }
            units += u64::from(requested);
        }
        Ok(units)
    }

    /// Returns the usable quantity of an item, or zero if it is absent.
    pub fn quantity(&self, item: &str) -> u32 {
        self.stacks
            .iter()
            .find(|stack| stack.item.as_str() == item)
            .map_or(0, |stack| stack.quantity)
    }

    fn subtract_selection(&mut self, selected: &HashMap<ItemId, u32>) {
        self.stacks.retain_mut(|stack| {
            stack.quantity -= selected.get(&stack.item).copied().unwrap_or(0);
            stack.quantity > 0
        });
    }

    /// Adds usable cargo without checking the hold's weight limit.
    pub fn add(&mut self, item: &str, quantity: u32) {
        Self::add_to(&mut self.stacks, item, quantity);
    }

    /// Adds cargo reserved for salvage without counting it toward the hold's weight limit.
    pub fn add_hidden(&mut self, item: &str, quantity: u32) {
        Self::add_to(&mut self.hidden_stacks, item, quantity);
    }

    /// Adds a nonzero quantity, merging it into the existing stack for that item.
    fn add_to(stacks: &mut Vec<ItemStack>, item: &str, quantity: u32) {
        if quantity == 0 {
            return;
        }

        // Add quantity to inventory stack if it already exists
        if let Some(stack) = stacks.iter_mut().find(|stack| stack.item.as_str() == item) {
            stack.quantity += quantity;
        } else {
            stacks.push(ItemStack {
                item: item.into(),
                quantity,
            });
        }
    }

    /// Adds another inventory's usable cargo, as when debris piles share a tile.
    pub fn merge(&mut self, incoming: Inventory) {
        for stack in incoming.stacks {
            self.add(stack.item.as_str(), stack.quantity);
        }
    }

    /// Builds a salvage inventory from guaranteed hidden cargo and a random share of usable cargo.
    pub fn surviving_cargo(&self, rng: &mut impl rand::RngExt) -> Option<Self> {
        // 50% chance to drop anything inside normal inventory
        let ordinary_drop = rng.random_bool(0.5);
        if !ordinary_drop && self.hidden_stacks.is_empty() {
            return None;
        }

        let mut cargo = Self::default();

        if ordinary_drop {
            for stack in &self.stacks {
                let surviving = rng.random_range(0..=stack.quantity);
                cargo.add(stack.item.as_str(), surviving);
            }
        }

        // Hidden inventory is always dropped (inside normal inventory)
        for stack in &self.hidden_stacks {
            cargo.add(stack.item.as_str(), stack.quantity);
        }

        trace!("Surviving cargo : {:#?}", cargo);

        Some(cargo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::item_catalog::{test_item_catalog, REPAIR_KIT_ID};

    const SCRAP: &str = "item_scrap";
    const SPICES: &str = "item_spices";

    fn contents(inventory: &Inventory) -> Vec<(&str, u32)> {
        inventory
            .stacks()
            .iter()
            .map(|stack| (stack.item.as_str(), stack.quantity))
            .collect()
    }

    #[test]
    fn transfer_merges_kits_and_leaves_unselected_stock() {
        let mut source = Inventory::default();
        source.add(REPAIR_KIT_ID, 1);
        source.add(SCRAP, 3);
        let mut ship = Inventory::with_capacity(70);
        ship.add(REPAIR_KIT_ID, 1);
        ship.add_hidden(SCRAP, 100);

        let items = test_item_catalog();
        let selected = HashMap::from([(REPAIR_KIT_ID.into(), 1), (SCRAP.into(), 2)]);
        assert_eq!(source.transfer_to(&mut ship, &selected, &items), Ok(3));
        assert_eq!(contents(&ship), [(REPAIR_KIT_ID, 2), (SCRAP, 2)]);
        assert_eq!(ship.used_weight(&items), 70);
        assert_eq!(contents(&source), [(SCRAP, 1)]);
    }

    #[test]
    fn over_capacity_rejects_all_then_exact_fit_succeeds() {
        let mut source = Inventory::default();
        source.add(SCRAP, 5);
        let mut ship = Inventory::with_capacity(1000);
        ship.add(SCRAP, 97);

        let items = test_item_catalog();
        let mut selected = HashMap::from([(SCRAP.into(), 4)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected, &items),
            Err(TransferError::CapacityExceeded {
                projected_weight: 1010,
                capacity: 1000
            })
        );
        assert_eq!(contents(&ship), [(SCRAP, 97)]);
        assert_eq!(contents(&source), [(SCRAP, 5)]);

        selected.insert(SCRAP.into(), 3);
        assert_eq!(source.transfer_to(&mut ship, &selected, &items), Ok(3));
        assert_eq!(ship.used_weight(&items), 1000);
        assert_eq!(contents(&source), [(SCRAP, 2)]);
    }

    #[test]
    fn hidden_stock_cannot_satisfy_a_selection() {
        let mut source = Inventory::default();
        source.add(SCRAP, 5);
        source.add_hidden(REPAIR_KIT_ID, 1);
        let mut ship = Inventory::default();

        let selected = HashMap::from([(REPAIR_KIT_ID.into(), 1), (SCRAP.into(), 2)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected, &test_item_catalog()),
            Err(TransferError::InsufficientStock {
                item: REPAIR_KIT_ID.into(),
                requested: 1,
                available: 0
            })
        );
        assert_eq!(contents(&source), [(SCRAP, 5)]);
        assert_eq!(source.hidden_stacks[0].quantity, 1);
        assert!(ship.stacks().is_empty());
    }

    #[test]
    fn zero_quantities_are_a_no_op() {
        let mut source = Inventory::default();
        source.add(SCRAP, 1);
        let mut ship = Inventory::with_capacity(0);
        let items = test_item_catalog();
        for selected in [
            HashMap::new(),
            HashMap::from([(SCRAP.into(), 0), (SPICES.into(), 0)]),
        ] {
            assert_eq!(source.transfer_to(&mut ship, &selected, &items), Ok(0));
        }
        assert_eq!(contents(&source), [(SCRAP, 1)]);
        assert!(ship.stacks().is_empty());
    }

    #[test]
    fn weightless_cargo_cannot_overflow_the_destination_stack() {
        let items = test_item_catalog();
        let item = "item_badge";
        let mut source = Inventory::default();
        source.add(item, 1);
        let mut destination = Inventory::with_capacity(0);
        destination.add(item, u32::MAX);

        assert_eq!(
            source.transfer_to(&mut destination, &HashMap::from([(item.into(), 1)]), &items),
            Err(TransferError::QuantityOverflow { item: item.into() })
        );
        assert_eq!(source.quantity(item), 1);
        assert_eq!(destination.quantity(item), u32::MAX);
    }

    #[test]
    fn item_stack_serializes_as_an_id_and_quantity() {
        let stack = ItemStack {
            item: "item_coil".into(),
            quantity: 2,
        };
        let serialized = ron::to_string(&stack).unwrap();
        assert_eq!(serialized, r#"(item:"item_coil",quantity:2)"#);
        let restored: ItemStack = ron::from_str(&serialized).unwrap();
        assert_eq!(
            (restored.item, restored.quantity),
            (stack.item, stack.quantity)
        );
    }

    #[test]
    fn discard_is_atomic_and_uses_only_real_stock_even_when_over_capacity() {
        let mut cargo = Inventory::with_capacity(10);
        cargo.add(SCRAP, 5);
        cargo.add(REPAIR_KIT_ID, 1);
        cargo.add_hidden(REPAIR_KIT_ID, 3);
        let mut selected = HashMap::from([(SCRAP.into(), 2), (REPAIR_KIT_ID.into(), 2)]);
        assert_eq!(
            cargo.discard(&selected),
            Err(TransferError::InsufficientStock {
                item: REPAIR_KIT_ID.into(),
                requested: 2,
                available: 1,
            })
        );
        assert_eq!(contents(&cargo), [(SCRAP, 5), (REPAIR_KIT_ID, 1)]);

        selected.insert(REPAIR_KIT_ID.into(), 1);
        assert_eq!(cargo.discard(&selected), Ok(()));
        assert_eq!(contents(&cargo), [(SCRAP, 3)]);
        assert_eq!(cargo.hidden_stacks[0].quantity, 3);
    }

    #[test]
    fn weight_above_u32_max_does_not_wrap() {
        let mut source = Inventory::default();
        source.add(REPAIR_KIT_ID, u32::MAX);
        let weight = u64::from(u32::MAX) * 25;
        let items = test_item_catalog();
        assert_eq!(source.used_weight(&items), weight);

        let mut ship = Inventory::default();
        ship.add(SPICES, 1);
        let selected = HashMap::from([(REPAIR_KIT_ID.into(), u32::MAX)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected, &items),
            Err(TransferError::CapacityExceeded {
                projected_weight: weight + 1,
                capacity: u32::MAX
            })
        );
        assert_eq!(contents(&source), [(REPAIR_KIT_ID, u32::MAX)]);
        assert_eq!(contents(&ship), [(SPICES, 1)]);
    }
}
