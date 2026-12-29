#version 300 es
precision highp float;
precision highp int;
uniform ivec4 k;
uniform uvec4 n;
in highp vec4 v;
out vec4 o;
void main() {
uvec2 i = max(n.xy, uvec2(3u));
o = vec4(vec2(i) * 0.1, 0.0, 1.0);
}
