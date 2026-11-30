/// The identity of every object in the world. Unique across all object types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u32);

/// Hands out ids one after another.
#[derive(Debug, Default)]
pub struct IdGen(u32);

impl IdGen {
    pub fn issue(&mut self) -> Id {
        self.0 += 1;
        Id(self.0)
    }
}
