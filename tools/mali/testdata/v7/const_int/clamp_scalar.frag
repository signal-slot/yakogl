#version 300 es
precision highp float;
precision highp int;
uniform ivec4 k;
uniform uvec4 n;
in highp vec4 v;
out vec4 o;
void main() {
int i = clamp(k.x, -2, 5);
o = vec4(float(i) * 0.1);
}
