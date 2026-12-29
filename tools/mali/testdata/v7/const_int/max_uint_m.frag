#version 300 es
precision mediump float;
precision mediump int;
uniform ivec4 k;
uniform uvec4 n;
in highp vec4 v;
out vec4 o;
void main() {
uint i = max(n.x, 3u);
o = vec4(float(i) * 0.1);
}
