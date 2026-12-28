#version 300 es
// look-ups in a vertex shader: level 0 without one
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp sampler3D u_t;
uniform highp isampler2D u_i;
uniform highp sampler2DShadow u_d;
in vec4 a_pos;
in vec4 a_v;
uniform float u_l;
out vec4 v_v;
void main() {
    gl_Position = a_pos;
    vec4 c = texture(u_a, a_v.xyz);
    c += textureLod(u_t, a_v.xyz, u_l);
    c += vec4(texture(u_i, a_v.xy));
    c += vec4(texture(u_d, a_v.xyz));
    c += textureOffset(u_s, a_v.xy, ivec2(1, 2));
    v_v = c;
}
