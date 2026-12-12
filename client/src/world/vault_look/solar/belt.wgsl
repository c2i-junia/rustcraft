// The ring of asteroids from afar (`BeltMaterial` in `belt.rs`): squares turned to the camera,
// specks of rock lit by the sun and soft clouds of dust, added to the sky.

#import bevy_pbr::{
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
}

struct BeltParams {
    // The middle of the Earth in the map, and its radius
    centre: vec4<f32>,
    // Toward the sun, and how bright the ring is drawn
    sun: vec4<f32>,
    // The turn of the directions of space in the map
    turn: vec4<f32>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> belt: BeltParams;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) corner: vec2<f32>,
    // Its size in blocks, and how bright it is, below 0 for the dust
    @location(2) look: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
}

fn turned(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

// How bright a speck and a cloud of dust are, lit by the sun
const SPECK: vec3<f32> = vec3(0.62, 0.56, 0.5);
const DUST: vec3<f32> = vec3(0.0085, 0.0075, 0.0066);

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    let at_ring = turned(belt.turn, vertex.position);
    let at = belt.centre.xyz + at_ring;
    let to = at - view.world_position;
    let distance = length(to);
    let dust = vertex.look.y < 0.0;

    // In the shadow of the Earth, nothing lights it
    let behind = -dot(at_ring, belt.sun.xyz);
    let aside = length(at_ring + belt.sun.xyz * behind);
    let lit = select(1.0, smoothstep(0.9, 1.05, aside / belt.centre.w), behind > 0.0);
    // Brighter toward the sun for the dust, away from it for the rocks
    let toward = dot(to / distance, belt.sun.xyz);

    // At least a pixel wide, and then the dimmer the smaller it is, and a rock never a block of
    // them
    let pixel = distance * 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    let largest = select(1.6 * pixel, vertex.look.x, dust);
    let half_size = max(min(vertex.look.x * 0.5, largest), pixel * 0.7);
    let covers = min(vertex.look.x * 0.5 / half_size, 1.0);

    var color: vec3<f32>;
    if dust {
        color = DUST * (0.7 + 1.6 * pow(max(toward, 0.0), 4.0)) * min(0.05 * distance / vertex.look.x, 1.0)
            * smoothstep(300.0, 1600.0, distance);
    } else {
        // the true rocks take over where the chunks are
        color = SPECK * vertex.look.y * (0.35 + 0.65 * (0.5 - 0.5 * toward)) * covers
            * smoothstep(180.0, 420.0, distance);
    }
    var out: VertexOutput;
    out.color = vec4(color * lit * belt.sun.w, select(0.0, 1.0, dust));
    if all(out.color.rgb <= vec3(0.0)) {
        // nothing to add: no square to fill
        out.position = vec4(0.0, 0.0, 0.0, 1.0);
        return out;
    }
    out.corner = vertex.corner;
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    out.position = position_world_to_clip(
        at + (right * vertex.corner.x + up * vertex.corner.y) * half_size,
    );
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let r = length(in.corner);
    let soft = max(1.0 - r, 0.0);
    // a rock is cut across two corners, so that they are not all squares
    let rock = select(0.0, 1.0, abs(in.corner.x + in.corner.y) < 1.5);
    return vec4(in.color.rgb * mix(rock, soft * soft, in.color.a), 0.0);
}
