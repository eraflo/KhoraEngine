use khora_macros::Component;

#[derive(Default, Component)]
#[component(domain = Physics)]
pub struct Mass(#[component(tolerance = 0.5)] pub f32);

fn main() {}
