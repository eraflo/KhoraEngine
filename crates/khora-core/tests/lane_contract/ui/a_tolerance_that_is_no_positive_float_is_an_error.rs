use khora_macros::Component;

#[derive(Default, Component)]
#[component(domain = Physics)]
pub struct Mass {
    #[component(tolerance = 0.0)]
    pub kilograms: f32,
    #[component(tolerance = "small")]
    pub stones: f32,
}

fn main() {}
