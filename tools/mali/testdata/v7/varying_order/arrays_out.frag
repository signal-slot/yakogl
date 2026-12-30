#version 300 es
layout(location = 0) out highp vec4 o_color;
in highp mat2 m;
in highp vec2 b[4];
in highp vec2 p;
void main() {
    o_color = vec4(p * b[2] + b[0], m * b[3] + b[1]);
}
