#version 300 es
in highp vec4 vertex;
out highp vec4 v;
void main() {
gl_Position = vertex;
v = vertex.yzwx * 0.5 + 0.25;
}
