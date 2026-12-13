//! Local village presentation: lightweight projected geometry, no satellite tiles.
use super::App;
use eframe::egui::{self, Color32, Pos2, Vec2, Stroke, Shape, Align2, FontId};

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    (x as u32).wrapping_mul(0x9e3779b9).rotate_left(13)
        .wrapping_add((y as u32).wrapping_mul(0x85ebca6b))
        .wrapping_add(seed).wrapping_mul(0xc2b2ae35).rotate_left(17)
}
fn rgb(r:u8,g:u8,b:u8)->Color32 { Color32::from_rgb(r,g,b) }
fn poly(p:&egui::Painter, points:Vec<Pos2>, color:Color32) {
    p.add(Shape::convex_polygon(points,color,Stroke::NONE));
}
impl App {
    pub(super) fn genesis_local_view(&mut self, ui:&mut egui::Ui) {
        let Some((lat,lon,year)) = self.genesis_local else { return; };
        let Some(s) = self.genesis.settlements.iter().find(|s| s.latitude==lat && s.longitude==lon && s.founded_at==year) else {
            self.genesis_local=None;
            self.genesis_status="Village no longer exists".into();
            ui.request_repaint();
            return;
        };
        let (population, food, wood, buildings)=(s.population,s.food,s.wood,s.buildings);
        let (rect, response)=ui.allocate_exact_size(ui.available_size(),egui::Sense::drag());
        if response.dragged() {
            self.genesis_local_pan += response.drag_delta();
            self.genesis_local_pan.x=self.genesis_local_pan.x.clamp(-1500.0,1500.0);
            self.genesis_local_pan.y=self.genesis_local_pan.y.clamp(-1500.0,1500.0);
        }
        let painter=ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect,0.0,rgb(24,45,43));
        let tile=(rect.width()/17.0).clamp(12.0,34.0)*self.genesis_local_zoom;
        let origin=rect.center()+self.genesis_local_pan;
        let project=|x:f32,y:f32,z:f32| origin+Vec2::new((x-y)*tile,(x+y)*tile*0.48-z*tile);
        let seed=(lat.to_bits() ^ lon.to_bits().rotate_left(19)) as u32;
        // Ground diamonds drawn back to front. Village occupies the central clearing.
        for sum in -22..=22 {
            for x in -11i32..=11 {
                let y=sum-x;
                if !(-11..=11).contains(&y) { continue; }
                let (a,b)=(x as f32,y as f32);
                let h=hash(x,y,seed);
                let river=x>=8+(y/5);
                let road=x==0 || y==0;
                let farm=(3..=6).contains(&x)&&(-3..=1).contains(&y);
                let color=if river { rgb(40,111+(h%15) as u8,131) }
                    else if road { rgb(169,146,98) }
                    else if farm { rgb(139+(h%20) as u8,121,54) }
                    else { rgb(76+(h%18) as u8,112+(h%25) as u8,66+(h%12) as u8) };
                poly(&painter,vec![project(a,b,0.0),project(a+1.0,b,0.0),project(a+1.0,b+1.0,0.0),project(a,b+1.0,0.0)],color);
                if farm {
                    for k in 1..4 {
                        let q=k as f32/4.0;
                        painter.line_segment([project(a+q,b+0.1,0.01),project(a+q,b+0.9,0.01)],Stroke::new(1.5,rgb(189,170,77)));
                    }
                }
            }
        }
        // Place the first 48 visible houses in a deterministic grid; remaining buildings are counted in HUD.
        let mut objects: Vec<(f32,f32,bool)>=Vec::new();
        for x in -10i32..=7 {
            for y in -10i32..=10 {
                if (x.abs()>6 || y.abs()>6) && x!=0 && y!=0 && hash(x,y,seed)%5==0 {
                    objects.push((x as f32+0.5,y as f32+0.5,false));
                }
            }
        }
        let mut slots=Vec::new();
        for x in -5i32..=5 {
            for y in -5i32..=5 {
                if x==0 || y==0 || ((3..=6).contains(&x)&&(-3..=1).contains(&y)) { continue; }
                slots.push((x,y));
            }
        }
        slots.sort_by_key(|&(x,y)| (x*x+y*y,x,y));
        for &(x,y) in slots.iter().take(buildings.min(48) as usize) {
            objects.push((x as f32+0.5,y as f32+0.5,true));
        }
        objects.sort_by(|a,b| (a.0+a.1).total_cmp(&(b.0+b.1)));
        for (x,y,house) in objects {
            let p=project(x,y,0.0);
            painter.circle_filled(p+Vec2::new(tile*0.15,tile*0.12),tile*0.35,Color32::from_black_alpha(50));
            if house {
                let a=x-0.32; let b=y-0.32; let c=x+0.32; let d=y+0.32;
                let z=0.42;
                poly(&painter,vec![project(c,b,0.0),project(c,d,0.0),project(c,d,z),project(c,b,z)],rgb(151,113,72));
                poly(&painter,vec![project(a,d,0.0),project(c,d,0.0),project(c,d,z),project(a,d,z)],rgb(216,183,128));
                let ridge=z+0.30;
                poly(&painter,vec![project(a,b,z),project(a,d,z),project(x,d,ridge),project(x,b,ridge)],rgb(169,75,47));
                poly(&painter,vec![project(x,b,ridge),project(x,d,ridge),project(c,d,z),project(c,b,z)],rgb(115,48,35));
                painter.line_segment([project(x,b,ridge),project(x,d,ridge)],Stroke::new(1.0,rgb(227,135,74)));
                poly(&painter,vec![project(a,d,z),project(c,d,z),project(x,d,ridge)],rgb(190,119,71));
                painter.line_segment([project(x,d,0.0),project(x,d,0.22)],Stroke::new((tile*0.10).max(2.0),rgb(71,48,34)));
            } else {
                painter.line_segment([p,project(x,y,0.55)],Stroke::new((tile*0.11).max(1.0),rgb(93,65,41)));
                for (z,r) in [(0.40,0.33),(0.65,0.28),(0.87,0.19)] {
                    painter.circle_filled(project(x,y,z),tile*r,rgb(41,100+(z*25.0) as u8,54));
                }
            }
        }
        // Representative inhabitants move along roads and into fields; simulation remains aggregate.
        let t=if self.genesis_running { ui.input(|i| i.time) as f32 } else { self.genesis.year as f32 };
        for i in 0..(population/8).clamp(1,32) {
            let phase=(t*0.7+i as f32*1.73).rem_euclid(16.0)-8.0;
            let (x,y)=if i%2==0 {(phase,0.25)} else {(0.25,phase)};
            let p=project(x,y,0.0);
            painter.circle_filled(p,tile*0.08,Color32::from_black_alpha(90));
            painter.line_segment([p,project(x,y,0.17)],Stroke::new((tile*0.09).max(2.0),if i%3==0 {rgb(216,146,66)} else {rgb(92,151,197)}));
            painter.circle_filled(project(x,y,0.23),(tile*0.05).max(1.5),rgb(235,193,145));
        }
        let info=egui::Rect::from_min_size(rect.min+Vec2::splat(8.0),Vec2::new((rect.width()-16.0).max(0.0),54.0));
        painter.rect_filled(info,8.0,Color32::from_black_alpha(170));
        painter.text(info.min+Vec2::new(10.0,8.0),Align2::LEFT_TOP,format!("VILLAGE  |  {} people",population),FontId::proportional(15.0),rgb(245,211,145));
        painter.text(info.min+Vec2::new(10.0,30.0),Align2::LEFT_TOP,format!("Food {}  •  Wood {}  •  Homes {}",food,wood,buildings),FontId::proportional(12.0),Color32::WHITE);
        if self.genesis_running { ui.request_repaint_after(std::time::Duration::from_millis(33)); }
    }
}
