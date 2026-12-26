use khora_macros::Component;

#[derive(Default, Component)]
#[component(domain = Physics)]
pub struct Mass {
    #[component(skip, merge = "relative")]
    pub cache: u64,
    #[component(whole, skip)]
    pub scratch: u64,
    pub kilograms: f32,
}

fn main() {}
