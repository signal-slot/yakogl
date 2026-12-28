#version 300 es
// gradients of a cube map (nir_lower_tex lower_gradient_cube_map)
precision highp float;
precision highp int;
uniform highp samplerCube u_c;
uniform highp samplerCubeShadow u_d;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = textureGrad(u_c, v_v.xyz, v_v.yzw, v_v.zyx);
    c += vec4(textureGrad(u_d, v_v, v_v.yzw, v_v.zyx));
    o_color = c;
}
