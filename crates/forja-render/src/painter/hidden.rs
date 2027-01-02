//! Pictures that nobody sees, which only make ready what the next ones need.

use forja_schema::SlowThing;

use super::{COARSE_FROM, Painter};
use crate::first_time::FirstTime;
use crate::late::get_ready;
use crate::view::Stage;
use crate::{Frame, LEAST_RESOLUTION, Quality};

/// Width and height of the pictures that only prepare a look. Not a power of two, as those of most
/// windows are not, because the software driver prepares each kind apart.
const HIDDEN_SIDE: u32 = 60;
/// The same of those that show what may come later, where particles may be coarse.
const FIRST_TIME_SIDE: u32 = COARSE_FROM + 2;

impl Painter {
    /// Draws `frame` with each look that it may have later where nobody sees it, because what draws them is
    /// made with the first picture that needs it, and the graphics card may finish it when it is used.
    pub(super) fn prepare_looks(&self, encoder: &mut wgpu::CommandEncoder, frame: &Frame) {
        let mut looks = self.looks.take();
        looks.retain(|look| frame.look.as_ref() != Some(look));
        let mut later: Vec<Frame> = looks
            .into_iter()
            .map(|look| {
                let frame = Frame { look: Some(look), ..frame.clone() };
                Frame { quality: frame.quality.with(Quality::of(&frame)), ..frame }
            })
            .collect();
        if self.enlarges.take() {
            let quality = Quality { resolution: LEAST_RESOLUTION, ..frame.quality };
            later.push(Frame { quality, ..frame.clone() });
        }
        if let Some(first) = self.first_time.take() {
            self.draw_first_time(encoder, &first, std::iter::once(frame).chain(&later));
            self.letters.prepare(&self.device, &self.queue, frame);
        }
        if later.is_empty() {
            return;
        }
        let hidden = self.create_picture(HIDDEN_SIDE, HIDDEN_SIDE);
        for frame in later {
            self.draw_things(encoder, &frame, &hidden, true);
        }
        self.forget_last();
    }

    /// Makes with every core the pipelines that the hidden pictures would make one by one.
    fn get_ready_for(&self, first: &FirstTime, frames: &[Frame]) {
        let mut stages = vec![Stage::Depth, Stage::Shadows];
        for frame in frames {
            let stage = Stage::of_picture(frame);
            let is_clean = self.small_size.is_none() && Quality::of(frame).clean;
            stages.extend(if is_clean { [Stage::First, stage.clean()] } else { [stage; 2] });
            stages.extend((!frame.rooms.is_empty()).then_some(Stage::Room));
            stages.extend(self.has_mirrors(frame).then_some(Stage::Shiny));
        }
        let mut late = self.models.late(&stages);
        late.extend(self.items.late(&stages));
        late.extend(self.coats.late(&stages, first.has_coated_cloth()));
        if first.has(SlowThing::SunShadows) || first.has(SlowThing::LampShadows) {
            // For when something has not moved for a while.
            self.copier();
        }
        if first.has(SlowThing::Cloth) {
            late.extend(self.cloths.late(&self.device, &stages));
        }
        if first.has(SlowThing::Hair) {
            late.extend(self.hairs.late(&self.device, &stages));
        }
        get_ready(&self.device, late);
    }

    /// Draws with each of `frames` one of each thing that may come later. Twice, because only the second
    /// picture knows what moved.
    fn draw_first_time<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        first: &FirstTime,
        frames: impl Iterator<Item = &'a Frame>,
    ) {
        let both = |frame| first.frames(frame, 0.0).into_iter().zip(first.frames(frame, 1.0));
        let all: Vec<_> = frames.flat_map(both).flat_map(<[Frame; 2]>::from).collect();
        self.get_ready_for(first, &all);
        let hidden = self.create_picture(FIRST_TIME_SIDE, FIRST_TIME_SIDE);
        for frame in all {
            let frame = Frame { quality: frame.quality.with(Quality::of(&frame)), ..frame };
            self.letters.prepare(&self.device, &self.queue, &frame);
            self.draw_things(encoder, &frame, &hidden, false);
        }
        // Nothing of them may stay in what is kept.
        self.forget_all();
        self.forget_last();
    }
}
