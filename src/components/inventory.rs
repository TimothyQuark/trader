use bevy::prelude::Component;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Scrap,
    Spices,
    Plastics,
    RepairKit,
}

impl ItemKind {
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

    // Credits per item unit
    pub fn base_value(self) -> u32 {
        match self {
            Self::Scrap => 10,
            Self::Spices => 100,
            Self::Plastics => 25,
            Self::RepairKit => 100,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ItemStack {
    pub kind: ItemKind,
    pub quantity: u32,
}

#[derive(Component, Debug, Default)]
pub struct Inventory {
    stacks: Vec<ItemStack>,        // Real inventory that can be used
    hidden_stacks: Vec<ItemStack>, // Hidden inventory, used for guaranteed drops and other systems
}

#[derive(Component)]
pub struct Debris;

impl Inventory {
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
