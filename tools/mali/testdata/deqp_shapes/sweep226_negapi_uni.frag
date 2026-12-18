#version 300 es
precision mediump float;
precision mediump int;
precision mediump sampler2D;
uniform vec4 vec4_v;
uniform ivec4 ivec4_f;
uniform uvec4 uvec4_f;
uniform sampler2D sampler_f;
out vec4 o_color;
void main() {
    o_color = vec4_v + vec4(ivec4_f) + vec4(uvec4_f) + texture(sampler_f, vec2(0.5));
}
