use std::collections::HashMap;

use bevy::prelude::Component;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum ItemKind {
    Scrap,
    Spices,
    Plastics,
    RepairKit,
}

impl ItemKind {
    // Bridge the existing inventory enum to the catalog until stacks store item IDs.
    pub(crate) const fn catalog_id(self) -> &'static str {
        match self {
            Self::Scrap => "item_scrap",
            Self::Spices => "item_spices",
            Self::Plastics => "item_plastics",
            Self::RepairKit => "item_repair_kit",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Scrap => "Scrap",
            Self::Spices => "Spices",
            Self::Plastics => "Plastics",
            Self::RepairKit => "Repair Kit",
        }
    }

    // Weight per item unit
    pub fn unit_weight(self) -> u32 {
        match self {
            Self::Scrap => 10,
            Self::Spices => 1,
            Self::Plastics => 5,
            Self::RepairKit => 25,
        }
    }

    fn weight_for(self, quantity: u32) -> u64 {
        u64::from(quantity) * u64::from(self.unit_weight())
    }

    // Credits per item unit
    pub fn base_credits(self) -> u32 {
        match self {
            Self::Scrap => 10,
            Self::Spices => 100,
            Self::Plastics => 25,
            Self::RepairKit => 100,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemStack {
    pub kind: ItemKind,
    pub quantity: u32,
}

impl ItemStack {
    // This exists because in the future there
    // may be weight modifiers
    pub fn total_weight(&self) -> u64 {
        self.kind.weight_for(self.quantity)
    }

    // Modifiers may change this equation in future
    // e.g. bartering skill
    pub fn total_credits(&self) -> u64 {
        u64::from(self.kind.base_credits()) * u64::from(self.quantity)
    }
}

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

#[derive(Component)]
pub struct Debris;

#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    InsufficientStock {
        kind: ItemKind,
        requested: u32,
        available: u32,
    },
    CapacityExceeded {
        projected_weight: u64,
        capacity: u32,
    },
}

impl Inventory {
    // Returns a new inventory object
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

    pub fn used_weight(&self) -> u64 {
        self.stacks().iter().map(ItemStack::total_weight).sum()
    }

    /// Move the entire selection or leave both inventories untouched.
    /// Returns the number of real cargo units moved.
    pub fn transfer_to(
        &mut self,
        destination: &mut Self,
        selected: &HashMap<ItemKind, u32>,
    ) -> Result<u64, TransferError> {
        let (units, weight) = self.selection_totals(selected)?;
        if units == 0 {
            return Ok(0);
        }
        let projected_weight = destination.used_weight() + weight;
        if projected_weight > u64::from(destination.capacity) {
            return Err(TransferError::CapacityExceeded {
                projected_weight,
                capacity: destination.capacity,
            });
        }

        for stack in &self.stacks {
            let quantity = selected.get(&stack.kind).copied().unwrap_or(0);
            destination.add(stack.kind, quantity);
        }
        self.subtract_selection(selected);
        Ok(units)
    }

    /// Discard the entire selection from real cargo, or leave it untouched if stock changed.
    pub fn discard(&mut self, selected: &HashMap<ItemKind, u32>) -> Result<(), TransferError> {
        self.selection_totals(selected)?;
        self.subtract_selection(selected);
        Ok(())
    }

    fn selection_totals(
        &self,
        selected: &HashMap<ItemKind, u32>,
    ) -> Result<(u64, u64), TransferError> {
        let mut units = 0;
        let mut weight = 0;
        for (&kind, &requested) in selected {
            let available = self.quantity(kind);
            if requested > available {
                return Err(TransferError::InsufficientStock {
                    kind,
                    requested,
                    available,
                });
            }
            units += u64::from(requested);
            weight += kind.weight_for(requested);
        }
        Ok((units, weight))
    }

    pub fn quantity(&self, kind: ItemKind) -> u32 {
        self.stacks
            .iter()
            .find(|stack| stack.kind == kind)
            .map_or(0, |stack| stack.quantity)
    }

    fn subtract_selection(&mut self, selected: &HashMap<ItemKind, u32>) {
        self.stacks.retain_mut(|stack| {
            stack.quantity -= selected.get(&stack.kind).copied().unwrap_or(0);
            stack.quantity > 0
        });
    }

    /// Add item to real inventory
    pub fn add(&mut self, kind: ItemKind, quantity: u32) {
        Self::add_to(&mut self.stacks, kind, quantity);
    }

    /// Add item to hidden inventory
    pub fn add_hidden(&mut self, kind: ItemKind, quantity: u32) {
        Self::add_to(&mut self.hidden_stacks, kind, quantity);
    }

    fn add_to(stacks: &mut Vec<ItemStack>, kind: ItemKind, quantity: u32) {
        if quantity == 0 {
            return;
        }

        // Add quantity to inventory stack if it already exists
        if let Some(stack) = stacks.iter_mut().find(|stack| stack.kind == kind) {
            stack.quantity += quantity;
        } else {
            stacks.push(ItemStack { kind, quantity });
        }
    }

    // Merge inventories (e.g. multiple debris exist on same tile merge into one)
    pub fn merge(&mut self, incoming: Inventory) {
        for stack in incoming.stacks {
            self.add(stack.kind, stack.quantity);
        }
    }

    /// When entity with inventory is destroyed (e.g. Pirate ship),
    /// call this method for a list of lootable/items that survive destruction
    /// Some ships always drop certain items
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
                cargo.add(stack.kind, surviving);
            }
        }

        // Hidden inventory is always dropped (inside normal inventory)
        for stack in &self.hidden_stacks {
            cargo.add(stack.kind, stack.quantity);
        }

        println!("Surviving cargo : {:#?}", cargo);

        Some(cargo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ItemKind::{RepairKit, Scrap, Spices};

    fn contents(inventory: &Inventory) -> Vec<(ItemKind, u32)> {
        inventory
            .stacks()
            .iter()
            .map(|s| (s.kind, s.quantity))
            .collect()
    }

    #[test]
    fn transfer_merges_kits_and_leaves_unselected_stock() {
        let mut source = Inventory::default();
        source.add(RepairKit, 1);
        source.add(Scrap, 3);
        let mut ship = Inventory::with_capacity(70);
        ship.add(RepairKit, 1);
        ship.add_hidden(Scrap, 100);

        let selected = HashMap::from([(RepairKit, 1), (Scrap, 2)]);
        assert_eq!(source.transfer_to(&mut ship, &selected), Ok(3));
        assert_eq!(contents(&ship), [(RepairKit, 2), (Scrap, 2)]);
        assert_eq!(ship.used_weight(), 70);
        assert_eq!(contents(&source), [(Scrap, 1)]);
    }

    #[test]
    fn over_capacity_rejects_all_then_exact_fit_succeeds() {
        let mut source = Inventory::default();
        source.add(Scrap, 5);
        let mut ship = Inventory::with_capacity(1000);
        ship.add(Scrap, 97);

        let mut selected = HashMap::from([(Scrap, 4)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected),
            Err(TransferError::CapacityExceeded {
                projected_weight: 1010,
                capacity: 1000
            })
        );
        assert_eq!(contents(&ship), [(Scrap, 97)]);
        assert_eq!(contents(&source), [(Scrap, 5)]);

        selected.insert(Scrap, 3);
        assert_eq!(source.transfer_to(&mut ship, &selected), Ok(3));
        assert_eq!(ship.used_weight(), 1000);
        assert_eq!(contents(&source), [(Scrap, 2)]);
    }

    #[test]
    fn hidden_stock_cannot_satisfy_a_selection() {
        let mut source = Inventory::default();
        source.add(Scrap, 5);
        source.add_hidden(RepairKit, 1);
        let mut ship = Inventory::default();

        let selected = HashMap::from([(RepairKit, 1), (Scrap, 2)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected),
            Err(TransferError::InsufficientStock {
                kind: RepairKit,
                requested: 1,
                available: 0
            })
        );
        assert_eq!(contents(&source), [(Scrap, 5)]);
        assert_eq!(source.hidden_stacks[0].quantity, 1);
        assert!(ship.stacks().is_empty());
    }

    #[test]
    fn zero_quantities_are_a_no_op() {
        let mut source = Inventory::default();
        source.add(Scrap, 1);
        let mut ship = Inventory::with_capacity(0);
        for selected in [HashMap::new(), HashMap::from([(Scrap, 0), (Spices, 0)])] {
            assert_eq!(source.transfer_to(&mut ship, &selected), Ok(0));
        }
        assert_eq!(contents(&source), [(Scrap, 1)]);
        assert!(ship.stacks().is_empty());
    }

    #[test]
    fn discard_is_atomic_and_uses_only_real_stock_even_when_over_capacity() {
        let mut cargo = Inventory::with_capacity(10);
        cargo.add(Scrap, 5);
        cargo.add(RepairKit, 1);
        cargo.add_hidden(RepairKit, 3);
        let mut selected = HashMap::from([(Scrap, 2), (RepairKit, 2)]);
        assert_eq!(
            cargo.discard(&selected),
            Err(TransferError::InsufficientStock {
                kind: RepairKit,
                requested: 2,
                available: 1,
            })
        );
        assert_eq!(contents(&cargo), [(Scrap, 5), (RepairKit, 1)]);

        selected.insert(RepairKit, 1);
        assert_eq!(cargo.discard(&selected), Ok(()));
        assert_eq!(contents(&cargo), [(Scrap, 3)]);
        assert_eq!(cargo.hidden_stacks[0].quantity, 3);
    }

    #[test]
    fn weight_above_u32_max_does_not_wrap() {
        let mut source = Inventory::default();
        source.add(RepairKit, u32::MAX);
        let weight = u64::from(u32::MAX) * 25;
        assert_eq!(source.used_weight(), weight);

        let mut ship = Inventory::default();
        ship.add(Spices, 1);
        let selected = HashMap::from([(RepairKit, u32::MAX)]);
        assert_eq!(
            source.transfer_to(&mut ship, &selected),
            Err(TransferError::CapacityExceeded {
                projected_weight: weight + 1,
                capacity: u32::MAX
            })
        );
        assert_eq!(contents(&source), [(RepairKit, u32::MAX)]);
        assert_eq!(contents(&ship), [(Spices, 1)]);
    }
}
