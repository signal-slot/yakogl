#version 300 es
precision highp float;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = v_v;
}
