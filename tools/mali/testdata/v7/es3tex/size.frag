#version 300 es
// textureSize: the TEXTURE_SIZE sysval, minified by the level
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp sampler3D u_t;
uniform highp samplerCube u_c;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = vec4(textureSize(u_s, 0), textureSize(u_c, 1));
    c += vec4(textureSize(u_a, int(u_l)), 1);
    c += vec4(textureSize(u_t, int(v_v.x)), 1);
    o_color = c;
}
