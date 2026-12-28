#version 300 es
// gradients of a cube map (nir_lower_tex lower_gradient_cube_map)
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
