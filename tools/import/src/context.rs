use crate::extract::Extract;
use crate::geometry::Geometry;
use crate::project::Area;
use light::world::{IdGen, World};

/// What every building step needs: the data, the map and the world that is being filled.
pub struct Context<'a> {
    pub geometry: Geometry<'a>,
    pub ids: IdGen,
    pub world: World,
}

impl<'a> Context<'a> {
    pub fn new(data: &'a Extract, area: &'a Area) -> Self {
        Self { geometry: Geometry { data, area }, ids: IdGen::default(), world: World::new(area.bounds()) }
    }

    pub fn data(&self) -> &'a Extract {
        self.geometry.data
    }

    pub fn area(&self) -> &'a Area {
        self.geometry.area
    }
}
