#version 100
attribute vec4 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
varying vec2 v_w;
void main() {
    gl_Position = a_pos;
    v_uv = a_uv;
    v_w = a_pos.xy;
}
