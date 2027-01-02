// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! One column of a page, the page's own or shared with a photo until written.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use crate::ecs::AnyVec;

/// One column of a page, read as a [`AnyVec`].
///
/// A photo of the world shares it. The first write to a shared column copies it, so
/// what the photo holds never moves; two holders of the same values hold the same column.
/// See the book: concepts/saves.md, "A photo of the world".
pub struct PageColumn(Values);

impl PageColumn {
    /// Creates a column holding `values`, its own.
    pub fn new(values: Box<dyn AnyVec>) -> Self {
        Self(Values::Own(values))
    }

    /// Returns another column of the same values, shared until one of the two is written.
    pub fn share(&mut self) -> Self {
        if let Values::Own(values) = &mut self.0 {
            self.0 = Values::Shared(values.move_into_arc());
        }
        self.clone()
    }

    /// Returns whether this column and `other` hold the same values: neither was written since
    /// they were shared.
    pub(crate) fn is_one_with(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Values::Shared(own), Values::Shared(other)) => {
                std::ptr::addr_eq(Arc::as_ptr(own), Arc::as_ptr(other))
            }
            _ => false,
        }
    }

    /// Makes the values this column's own, copying them while someone else holds them.
    ///
    /// A component whose `Clone` panics leaves the column as it was.
    pub(crate) fn make_own(&mut self) {
        if let Values::Shared(values) = &mut self.0 {
            let own = match Arc::get_mut(values) {
                Some(values) => values.move_into_box(),
                None => values.copied(),
            };
            self.0 = Values::Own(own);
        }
    }

    /// Drops every row past the first `len`, copying nothing when there is none.
    pub(crate) fn cut(&mut self, len: usize) {
        if self.len() > len {
            self.truncate(len);
        }
    }
}

impl Clone for PageColumn {
    /// Returns a column of the same values: shared if this one is, else a copy.
    fn clone(&self) -> Self {
        Self(match &self.0 {
            Values::Own(values) => Values::Own(values.copied()),
            Values::Shared(values) => Values::Shared(Arc::clone(values)),
        })
    }
}

impl Deref for PageColumn {
    type Target = dyn AnyVec;

    #[inline]
    fn deref(&self) -> &Self::Target {
        match &self.0 {
            Values::Own(values) => values.as_ref(),
            Values::Shared(values) => values.as_ref(),
        }
    }
}

impl DerefMut for PageColumn {
    /// Returns the values, writable, made this column's own first.
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        if matches!(self.0, Values::Shared(_)) {
            part(self);
        }
        match &mut self.0 {
            Values::Own(values) => values.as_mut(),
            Values::Shared(_) => unreachable!("made its own above"),
        }
    }
}

impl AsRef<dyn AnyVec> for PageColumn {
    fn as_ref(&self) -> &(dyn AnyVec + 'static) {
        &**self
    }
}

impl AsMut<dyn AnyVec> for PageColumn {
    fn as_mut(&mut self) -> &mut (dyn AnyVec + 'static) {
        &mut **self
    }
}

/// Who holds a column's values.
enum Values {
    /// This column alone.
    Own(Box<dyn AnyVec>),
    /// Whoever it was shared with too, while they keep it.
    Shared(Arc<dyn AnyVec>),
}

/// Makes `column` its own, out of the way of the writes to one that is.
#[cold]
#[inline(never)]
fn part(column: &mut PageColumn) {
    column.make_own();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(column: &PageColumn) -> &Vec<u32> {
        column.as_any().downcast_ref().expect("numbers")
    }

    fn push(column: &mut PageColumn, value: u32) {
        let values = column.as_any_mut().downcast_mut::<Vec<u32>>();
        values.expect("numbers").push(value);
    }

    #[test]
    fn a_shared_column_is_one_until_either_is_written() {
        let mut column = PageColumn::new(Box::new(vec![1_u32, 2]));
        let mut other = column.share();
        assert!(std::ptr::eq(numbers(&column), numbers(&other)));
        push(&mut other, 3);
        assert_eq!(*numbers(&column), [1, 2]);
        assert_eq!(*numbers(&other), [1, 2, 3]);
    }

    #[test]
    fn a_column_no_one_else_holds_any_more_moves_no_value() {
        let mut column = PageColumn::new(Box::new(vec![1_u32, 2]));
        let before = numbers(&column).as_ptr();
        drop(column.share());
        column.make_own();
        assert_eq!(numbers(&column).as_ptr(), before);
    }

    #[test]
    fn cutting_a_shared_column_with_nothing_spare_keeps_it_shared() {
        let mut column = PageColumn::new(Box::new(vec![1_u32, 2]));
        let other = column.share();
        column.cut(2);
        assert!(std::ptr::eq(numbers(&column), numbers(&other)));
        column.cut(1);
        assert_eq!(*numbers(&column), [1]);
        assert_eq!(*numbers(&other), [1, 2]);
    }
}
