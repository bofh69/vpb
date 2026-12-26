// Matte surfaces lit by the sun, the sky and the lamps. It replaces Bevy's
// render/pbr.wesl, and does without the reflections that these models do not
// need but that take most of the time to draw.
//
// How it reads the lamps, spotlights and shadows follows Bevy's own shaders in
// bevy_pbr (https://github.com/bevyengine/bevy), by Bevy's contributors, which
// are licensed under MIT or Apache-2.0. Those texts are in assets/LICENSES.txt.

import package::render::{
    clustered_forward as clustering,
    forward_io::{VertexOutput, FragmentOutput},
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings as view_bindings,
    mesh_view_types,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, main_pass_post_lighting_processing},
    pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_UNLIT_BIT},
    shadows,
};

const PER_PI: f32 = 0.31830988;

fn lamp(id: u32, position: vec3<f32>, normal: vec3<f32>, spot: bool) -> vec3<f32> {
    let light = &view_bindings::clustered_lights.data[id];
    let to_light = (*light).position_radius.xyz - position;
    let square = dot(to_light, to_light);
    let near = square * (*light).color_inverse_square_range.w;
    let facing = dot(normal, to_light);
    if near >= 1.0 || facing <= 0.0 {
        return vec3(0.0);
    }
    let per_distance = inverseSqrt(max(square, 0.0001));
    let falloff = 1.0 - near * near;
    var strength = falloff * falloff * facing * per_distance * per_distance * per_distance;
    if spot {
        let custom = (*light).light_custom_data;
        var direction = vec3(custom.x, 0.0, custom.y);
        direction.y = sqrt(max(0.0, 1.0 - dot(direction, direction)));
        if ((*light).flags & mesh_view_types::POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u {
            direction.y = -direction.y;
        }
        let cone = saturate(dot(-direction, to_light) * per_distance * custom.z + custom.w);
        strength *= cone * cone;
    }
    return (*light).color_inverse_square_range.rgb * strength;
}

fn matte(in: PbrInput) -> vec4<f32> {
    let view_z = dot(vec4(
        view_bindings::view.view_from_world[0].z,
        view_bindings::view.view_from_world[1].z,
        view_bindings::view.view_from_world[2].z,
        view_bindings::view.view_from_world[3].z,
    ), in.world_position);
    var light = vec3(0.0);

    let cluster = clustering::view_fragment_cluster_index(in.frag_coord.xy, view_z, in.is_orthographic);
    let ranges = clustering::unpack_clusterable_object_index_ranges(cluster);
    for (var i = ranges.first_point_light_index_offset; i < ranges.first_rect_light_index_offset; i++) {
        let spot = i >= ranges.first_spot_light_index_offset;
        light += lamp(clustering::get_clusterable_object_id(i), in.world_position.xyz, in.N, spot);
    }

    for (var i = 0u; i < view_bindings::lights.n_directional_lights; i++) {
        let sun = &view_bindings::lights.directional_lights[i];
        let facing = dot(in.N, (*sun).direction_to_light);
        if facing <= 0.0 {
            continue;
        }
        var shadow = 1.0;
        if (in.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u
                && ((*sun).flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
            shadow = shadows::fetch_directional_shadow(i, in.world_position, in.world_normal, view_z, in.frag_coord.xy);
        }
        light += (*sun).color.rgb * (facing * shadow);
    }

    let color = in.material.base_color;
    let all = light * PER_PI + view_bindings::lights.ambient_color.rgb;
    let emissive = in.material.emissive;
    let shine = emissive.rgb * mix(1.0, view_bindings::view.exposure, emissive.a);
    return vec4(color.rgb * all * view_bindings::view.exposure + shine * color.a, color.a);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var input = pbr_input_from_standard_material(in, is_front);
    input.material.base_color = alpha_discard(
        input.material.flags,
        input.material.alpha_cutoff,
        input.material.base_color,
    );
    var out: FragmentOutput;
    if (input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = matte(input);
    } else {
        out.color = input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(input, out.color);
    return out;
}
