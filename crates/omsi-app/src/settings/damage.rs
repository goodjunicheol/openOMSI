use crate::settings::Settings;
use omsi_sim::vehicle::{
    set_dent_strength, set_engine_damage, set_lamp_damage, set_realistic_damage,
    set_steering_damage,
};

impl Settings {
    /// Hand the damage switches to the simulation.
    pub(crate) fn apply_damage(&self) {
        set_realistic_damage(self.realistic_damage);
        set_lamp_damage(self.damage_lamps);
        set_steering_damage(self.damage_steering);
        set_engine_damage(self.damage_engine);
        set_dent_strength(self.dent_strength / 100.0);
        // (not damage, but the simulation's switches all go over here)
        omsi_sim::ai_traffic::junctions::set_keep_box_clear(self.ai_keep_box_clear);
    }

    /// Switch one of the damage settings by its menu id; the name it is saved under.
    pub(crate) fn set_damage(&mut self, id: &str, on: bool) -> &'static str {
        let (field, key) = match id {
            "damage_lamps" => (&mut self.damage_lamps, "damage_lamps"),
            "damage_steering" => (&mut self.damage_steering, "damage_steering"),
            "damage_engine" => (&mut self.damage_engine, "damage_engine"),
            _ => (&mut self.realistic_damage, "realistic_damage"),
        };
        *field = on;
        self.apply_damage();
        key
    }
}
