precision mediump float; attribute highp vec4 a; attribute highp vec4 vh; varying highp vec4 vo; uniform mat2 um;
mat2 z = mat2(0.25, 0.625, 1.0, 1.375);
vec4 r; void f() { r = vh * z[1].x; z = mat2(0.75, 1.125, 1.5, 1.875); }
void main() { f(); vo = vec4(z[0] + z[1], 0.5, 1.0) + r; gl_Position = a; }
