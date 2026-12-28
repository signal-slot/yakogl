#version 300 es
// look-ups in a vertex shader: level 0 without one
precision highp float;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = v_v;
}
