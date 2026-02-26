use std::{
    collections::HashMap,
    io::Write,
    process::{Command, Stdio},
};

use image::{GenericImageView};
use tiny_skia::{Paint, PathBuilder, PixmapMut};

struct WaterContainer {
    width: u64,
    height: u64,
    x: u64,
    y: u64,
}

impl WaterContainer {
    fn new(width: u64, height: u64, x: u64, y: u64) -> Self {
        Self {
            width,
            height,
            x,
            y,
        }
    }
}

struct DrainPolicy {
    container_from: usize,
    container_to: Vec<usize>,
    overflow_height: f64,
}

impl DrainPolicy {
    fn new(container_from: usize, container_to: Vec<usize>, overflow_height: f64) -> Self {
        DrainPolicy {
            container_from,
            container_to,
            overflow_height,
        }
    }
}

struct BalancePolicy {
    containers: Vec<usize>,
}

impl BalancePolicy {
    fn new(containers: Vec<usize>) -> Self {
        BalancePolicy { containers }
    }
}

struct Environment {
    containers: Vec<WaterContainer>,
    water_volume: Vec<f64>,
    water_motion: HashMap<(usize, usize), f64>,
    drains: Vec<DrainPolicy>,
    balances: Vec<BalancePolicy>,
}

impl Environment {
    fn new(
        containers: Vec<WaterContainer>,
        drains: Vec<DrainPolicy>,
        balances: Vec<BalancePolicy>,
    ) -> Self {
        let container_count = containers.len();
        if drains.iter().any(|d| d.container_from >= container_count) {
            panic!("泄露来源不存在");
        }
        if balances
            .iter()
            .any(|b| b.containers.iter().any(|t| *t >= container_count))
        {
            panic!("平衡条件的容器不存在");
        }
        Environment {
            containers,
            water_volume: vec![0.0; container_count],
            water_motion: HashMap::new(),
            drains,
            balances,
        }
    }

    fn step(&mut self) {
        for drain in &self.drains {
            let cfrom = &self.containers[drain.container_from];
            let h = self.water_volume[drain.container_from] / (cfrom.width as f64);
            if h > drain.overflow_height {
                let dv = (h - drain.overflow_height) * (cfrom.width as f64)
                    / (drain.container_to.len() as f64);
                let mut vback = 0.0;
                for &ti in &drain.container_to {
                    if ti >= self.containers.len() {
                        *self
                            .water_motion
                            .entry((drain.container_from, ti))
                            .or_insert(0.0) += dv;
                        continue;
                    }
                    let cto = &self.containers[ti];
                    let ctoh = self.water_volume[ti] / (cto.width as f64);
                    let ctodh = dv / (cto.width as f64);
                    if ctoh + ctodh > cto.height as f64
                        && self.drains.iter().all(|d| d.container_from != ti)
                    {
                        vback += dv;
                    } else {
                        self.water_volume[ti] += dv;
                        *self
                            .water_motion
                            .entry((drain.container_from, ti))
                            .or_insert(0.0) += dv;
                    }
                }
                self.water_volume[drain.container_from] =
                    drain.overflow_height * (cfrom.width as f64) + vback;
            }
        }
        for balance in &self.balances {
            let ys: Vec<f64> = balance
                .containers
                .iter()
                .map(|&i| {
                    (self.containers[i].y as f64)
                        + self.water_volume[i] / (self.containers[i].width as f64)
                })
                .collect();
            let ymin = *ys.iter().min_by(|a, b| a.partial_cmp(b).unwrap()).unwrap();
            let v_sum = ys
                .iter()
                .enumerate()
                .map(|(i, y)| (y - ymin) * (self.containers[i].width as f64))
                .sum::<f64>();
            let h_sum = v_sum
                / balance
                    .containers
                    .iter()
                    .map(|&i| self.containers[i].width as f64)
                    .sum::<f64>();
            balance.containers.iter().zip(ys).for_each(|(&i, yw)| {
                self.water_volume[i] += (h_sum - yw + ymin) * (self.containers[i].width as f64)
            });
        }
    }

    fn report(&self, img: &image::DynamicImage) -> Vec<u8> {
        let (iw, ih) = img.dimensions();
        let mut rgba_data = img.to_rgba8().into_raw();
        let mut pixmap = PixmapMut::from_bytes(&mut rgba_data, iw, ih).unwrap();

        let mut paint = Paint::default();
        paint.anti_alias = true;

        let whs: Vec<_> = self
            .containers
            .iter()
            .zip(&self.water_volume)
            .map(|(c, &v)| (v / c.width as f64) as f32)
            .collect();

        for (c, &wh) in self.containers.iter().zip(&whs) {
            paint.blend_mode = tiny_skia::BlendMode::Plus;
            paint.set_color_rgba8(0, 100, 255, 255);

            let mut pb = PathBuilder::new();
            pb.move_to(c.x as f32, (ih - c.y as u32) as f32);
            pb.line_to((c.x + c.width) as f32, (ih - c.y as u32) as f32);
            pb.line_to((c.x + c.width) as f32, (ih - c.y as u32) as f32 - wh);
            pb.line_to(c.x as f32, (ih - c.y as u32) as f32 - wh);
            let path = pb.finish().unwrap();

            pixmap.fill_path(
                &path,
                &paint,
                tiny_skia::FillRule::Winding,
                tiny_skia::Transform::identity(),
                None,
            );
        }
        for (&(cif, cit), &v) in self.water_motion.iter() {
            paint.blend_mode = tiny_skia::BlendMode::SourceOver;
            paint.set_color_rgba8(255, 155, 0, 255);

            let mut fx = iw as f32 / 2.0;
            let mut fy = 0.0;

            if cif < self.containers.len() {
                let cf = &self.containers[cif];
                fx = cf.x as f32 + cf.width as f32 / 2.0;
                fy = ih as f32 - cf.y as f32 - whs[cif] / 2.0;
            }

            let mut tx = iw as f32 / 2.0;
            let mut ty = ih as f32;

            if cit < self.containers.len() {
                let ct = &self.containers[cit];
                tx = ct.x as f32 + ct.width as f32 / 2.0;
                ty = ih as f32 - ct.y as f32 - whs[cit] / 2.0;
            }

            let mut pb = PathBuilder::new();

            // 1. 基本几何参数
            let dx = tx - fx;
            let dy = ty - fy;
            let distance = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx); // 计算旋转角度

            // 粗细映射逻辑（根据你的 v 的量级调整系数）
            let thickness = (v as f32 / 40.0).max(1.0);
            let head_size = thickness * 3.0; // 箭头三角形的大小

            // 2. 在相对坐标系中构建路径 (从 0,0 延伸到 distance,0)
            // 画箭杆 (从 0 到 终点减去箭头长度)
            let shaft_length = (distance - head_size).max(0.0);
            pb.push_rect(
                tiny_skia::Rect::from_xywh(0.0, -thickness / 2.0, shaft_length, thickness).unwrap(),
            );

            // 画箭头三角形
            pb.move_to(shaft_length, -head_size);
            pb.line_to(distance, 0.0);
            pb.line_to(shaft_length, head_size);
            pb.close();

            let path = pb.finish().unwrap();

            // 3. 应用变换并绘制
            // 先旋转，再平移到起始点 (fx, fy)
            let ts = tiny_skia::Transform::from_translate(fx, fy).pre_rotate(angle.to_degrees());

            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, ts, None);
        }

        rgba_data
    }

    fn clear_delta(&mut self) {
        self.water_motion = HashMap::new();
    }

    fn add_water(&mut self, amount: f64, target: usize) {
        self.water_volume[target] += amount;
        *self.water_motion.entry((100, target)).or_insert(0.0) += amount;
    }
}

fn main() {
    let mut env = Environment::new(
        vec![
            // 0
            WaterContainer::new(78, 40, 398, 374),
            WaterContainer::new(237, 17, 239, 414),
            WaterContainer::new(78, 9, 398, 431),
            WaterContainer::new(239, 18, 398, 440),
            WaterContainer::new(80, 22, 398, 458),
            // 5
            WaterContainer::new(79, 45, 208, 275),
            WaterContainer::new(15, 78, 345, 242),
            WaterContainer::new(152, 14, 208, 320),
            WaterContainer::new(78, 36, 208, 334),
            WaterContainer::new(89, 88, 484, 134),
            // 10
            WaterContainer::new(38, 9, 484, 222),
            WaterContainer::new(29, 9, 544, 222),
            WaterContainer::new(84, 107, 310, 133),
            WaterContainer::new(95, 97, 52, 26),
            WaterContainer::new(40, 16, 52, 123),
            // 15
            WaterContainer::new(36, 16, 111, 123),
        ],
        vec![
            DrainPolicy::new(0, vec![1], 40.0),
            DrainPolicy::new(1, vec![5], 0.0),
            DrainPolicy::new(1, vec![2], 17.0),
            DrainPolicy::new(5, vec![7], 45.0),
            DrainPolicy::new(7, vec![6], 0.0),
            DrainPolicy::new(7, vec![8], 14.0),
            DrainPolicy::new(8, vec![13, 12], 36.0),
            DrainPolicy::new(13, vec![14, 15], 97.0),
            DrainPolicy::new(14, vec![100], 16.0),
            DrainPolicy::new(15, vec![100], 16.0),
            DrainPolicy::new(12, vec![100], 107.0),
        ],
        vec![BalancePolicy::new(vec![14, 15])],
    );
    let img = image::open("origin_image.jpg").expect("图片打不开啦");
    let mut ffmpeg = Command::new("ffmpeg")
        .args([
            "-f", "rawvideo",
            "-pixel_format", "rgba",
            "-video_size", &format!("{}x{}", img.dimensions().0, img.dimensions().1),
            "-r", "30",
            "-i", "-",
            "-c:v", "libx264",
            "-pix_fmt", "yuv420p",
            "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2,format=yuv420p",
            "output.mp4",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ffmpeg_stdin = ffmpeg.stdin.take().unwrap();

    for i in 0..22000 {
        env.add_water(2.0, 0);
        env.step();

        if i % 50 == 0 {
            let data = env.report(&img);
            ffmpeg_stdin.write_all(&data).unwrap();
            ffmpeg_stdin.flush().unwrap();
            env.clear_delta();
        }
    }
    drop(ffmpeg_stdin);
    ffmpeg.wait().unwrap();
}
