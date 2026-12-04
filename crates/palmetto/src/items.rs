use alloc::string::String;
use alloc::vec::Vec;

use palmetto_rt::engine;
use palmetto_rt::layout::game as g;

use crate::{Error, Game, Ped, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Item(u32);

impl Item {
    pub const BODY_ARMOR: Item = Item(g::ITEM_BODY_ARMOR);
    pub const CURRENCY_CASH: Item = Item(0x7C40_7083);

    pub const fn from_hash(hash: u32) -> Self {
        Self(hash)
    }
    pub const fn hash(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemInfo {
    pub item: Item,
    pub kind: u32,
    pub is_weapon: bool,
    pub name: Option<String>,
}

pub const MAX_COUNT: u32 = 10_000;
pub const MAX_CASH_AMOUNT: u32 = 10_000_000;

impl Game<'_> {
    pub fn item_info(&self, item: Item) -> Option<ItemInfo> {
        let (kind, label) = engine::item_def(item.0)?;
        Some(ItemInfo {
            item,
            kind,
            is_weapon: kind == g::ITEM_TYPE_WEAPON,
            name: self.text(label),
        })
    }
}

impl Ped<'_> {
    fn inventory(&self) -> Result<usize> {
        let ped = self.live()?;
        match unsafe { engine::inventory(ped) } {
            0 => Err(Error::NoInventory),
            inv => Ok(inv),
        }
    }

    pub fn item_count(&self, item: Item) -> Result<u32> {
        let inv = self.inventory()?;
        Ok(unsafe { engine::item_count(inv, item.0) })
    }

    pub fn items(&self) -> Result<Vec<(Item, u32)>> {
        let inv = self.inventory()?;
        unsafe { Ok(engine::item_hashes(inv).into_iter().map(|h| (Item(h), engine::item_count(inv, h))).collect()) }
    }

    pub fn give_item(&self, item: Item, count: u32) -> Result<()> {
        if count == 0 || count > MAX_COUNT {
            return Err(Error::InvalidArgument("a count from 1 to 10000"));
        }
        let (kind, _) = engine::item_def(item.0).ok_or(Error::NotFound)?;
        if kind == g::ITEM_TYPE_WEAPON {
            return Err(Error::InvalidArgument("a weapon: use give_weapon"));
        }
        let inv = self.inventory()?;
        if unsafe { engine::give_items(inv, item.0, count) } {
            Ok(())
        } else {
            Err(Error::Refused("the inventory has no place for the item (e.g. no bag that takes consumables yet)"))
        }
    }

    pub fn remove_item(&self, item: Item, count: u32) -> Result<u32> {
        if count == 0 || count > MAX_COUNT {
            return Err(Error::InvalidArgument("a count from 1 to 10000"));
        }
        let inv = self.inventory()?;
        let have = unsafe { engine::item_count(inv, item.0) };
        if have == 0 {
            return Ok(0);
        }
        if unsafe { engine::take_items(inv, item.0, count.min(have)) } {
            Ok(have)
        } else {
            Err(Error::Refused("the inventory refused to give the item up"))
        }
    }

    pub fn set_item_count(&self, item: Item, count: u32) -> Result<()> {
        let have = self.item_count(item)?;
        match count.cmp(&have) {
            core::cmp::Ordering::Greater => self.give_item(item, count - have),
            core::cmp::Ordering::Less => self.remove_item(item, have - count).map(|_| ()),
            core::cmp::Ordering::Equal => Ok(()),
        }
    }

    pub fn give_armour(&self, count: u32) -> Result<()> {
        self.give_item(Item::BODY_ARMOR, count)
    }

    pub fn cash(&self) -> Result<u32> {
        self.item_count(Item::CURRENCY_CASH)
    }

    pub fn give_cash(&self, amount: u32) -> Result<()> {
        if amount == 0 || amount > MAX_CASH_AMOUNT {
            return Err(Error::InvalidArgument("a cash amount from 1 to 10000000"));
        }
        engine::item_def(Item::CURRENCY_CASH.0).ok_or(Error::NotFound)?;
        let inv = self.inventory()?;
        if unsafe { engine::give_items(inv, Item::CURRENCY_CASH.0, amount) } {
            Ok(())
        } else {
            Err(Error::Refused("the wallet couldn't accept more cash"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_by_hash() {
        assert_eq!(Item::BODY_ARMOR.hash(), 0xA4D3_299C);
        assert_eq!(Item::CURRENCY_CASH.hash(), palmetto_rt::hash::joaat("CURRENCY_CASH"));
        assert_eq!(Item::from_hash(5), Item(5));
    }
}
