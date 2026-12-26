use khora_macros::Component;

#[derive(Default, Component)]
#[component(domain = Physics)]
pub struct Mass {
    #[component(merge = "sum")]
    pub kilograms: f32,
    #[component(merge)]
    pub stones: f32,
}

fn main() {}
