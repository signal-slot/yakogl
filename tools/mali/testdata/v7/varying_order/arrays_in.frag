#version 300 es
layout(location = 0) out highp vec4 o_color;
in highp mat2 m; in highp vec2 b[4];
void main() {
 o_color = vec4(b[1] * b[2], m * b[3]);
}
