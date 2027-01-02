precision mediump float; attribute highp vec4 a; attribute highp vec4 b; varying highp vec4 vo; uniform highp vec4 uh; uniform bool q; uniform int n;
mediump vec3 w = vec3(0.0);
mat2 z;
void f2(float x) { z = mat2(1.00, 1.25, 1.50, 1.75); w.x = x; }
void main() {  f2(3.5); w.y = 1.5; vo = vec4(vec3((z[0] + z[1]).xy, z[1].y) + w, 1.0); gl_Position = b; }
