#version 300 es
precision highp float;
in vec4 v; uniform vec4 ua[3]; uniform int n; uniform sampler2D s; uniform highp sampler2DShadow sh; out vec4 o;
void main() {
o = v;
if (v.x > texture(s, ua[uint(n)].zy).x) o = v.yxzw;
}
