use light::generate;

const SEED: u64 = 42;

fn main() {
    let world = generate(SEED);
    println!("Light world (seed {SEED})");
    println!("  cities     {}", world.cities.len());
    println!("  districts  {}", world.districts.len());
    println!("  wards      {}", world.wards.len());
    println!("  buildings  {}", world.buildings.len());
    println!("  roads      {}", world.roads.len());
    println!("  rivers     {}", world.rivers.len());
    println!("  rails      {} ({} stations)", world.rails.len(), world.stations.len());
    println!("  greens     {}", world.greens.len());
}
