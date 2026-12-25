//! The serde keys of the canonical enums, listed once per enum.

/// Implements `ALL` and `key` for an enum from its serde keys, given in
/// declaration order.
macro_rules! keyed {
    ($name:ident { $($value:ident = $key:literal),+ $(,)? }) => {
        impl $name {
            /// Every value, in declaration order.
            pub const ALL: [Self; [$($key),+].len()] = [$(Self::$value),+];

            /// The serde key.
            #[must_use]
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$value => $key),+
                }
            }
        }
    };
}

pub(crate) use keyed;
