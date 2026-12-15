//! Session storage with a sparse list of slots touched since the last checkpoint.
use std::ops::{Deref, IndexMut};

pub(crate) struct Entries<T> {
    values: Vec<T>,
    dirty: Vec<usize>,
    deleted: Vec<u64>,
}

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self::restored(Vec::new())
    }
}

impl<T> Entries<T> {
    pub fn restored(values: Vec<T>) -> Self {
        Self {
            values,
            dirty: Vec::new(),
            deleted: Vec::new(),
        }
    }

    fn mark(&mut self, index: usize) {
        if let Err(slot) = self.dirty.binary_search(&index) {
            self.dirty.insert(slot, index);
        }
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty() || !self.deleted.is_empty()
    }

    pub fn push(&mut self, value: T) {
        self.dirty.push(self.values.len());
        self.values.push(value);
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index < self.values.len() {
            self.mark(index);
        }
        self.values.get_mut(index)
    }

    /// Applies an update that can report whether it touched saved data.
    pub fn update<R>(&mut self, index: usize, update: impl FnOnce(&mut T) -> (R, bool)) -> R {
        let (result, changed) = update(&mut self.values[index]);
        if changed {
            self.mark(index);
        }
        result
    }

    pub fn remove(&mut self, index: usize, key: impl FnOnce(&T) -> u64) -> T {
        let value = self.values.remove(index);
        self.deleted.push(key(&value));
        self.dirty.retain_mut(|slot| {
            if *slot == index {
                return false;
            }
            *slot -= usize::from(*slot > index);
            true
        });
        value
    }

    pub fn take_changes<R>(&mut self, capture: impl FnMut(&T) -> R) -> (Vec<R>, Vec<u64>) {
        let entries = &self.values;
        (
            self.dirty
                .drain(..)
                .map(|index| &entries[index])
                .map(capture)
                .collect(),
            std::mem::take(&mut self.deleted),
        )
    }
}

impl<T> Deref for Entries<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.values
    }
}

impl<T> std::ops::Index<usize> for Entries<T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        &self.values[index]
    }
}

impl<T> IndexMut<usize> for Entries<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        self.get_mut(index).expect("session slot")
    }
}

impl<'a, T> IntoIterator for &'a Entries<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}
