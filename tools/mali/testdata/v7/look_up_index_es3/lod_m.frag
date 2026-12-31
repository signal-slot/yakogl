#version 300 es
precision mediump float;
in vec4 v; uniform vec4 ua[3]; uniform int n; uniform sampler2D s; uniform highp sampler2DShadow sh; out vec4 o;
void main() {
o = v;
if (v.x > textureLod(s, ua[n].zy, 0.0).x) o = v.yxzw;
}
