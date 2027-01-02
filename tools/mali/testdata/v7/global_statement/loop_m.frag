precision mediump float; varying highp vec4 vh; uniform highp vec4 uh; uniform bool q; uniform int n;
vec3 w = vec3(0.0);
mat2 z;
void f() { z = mat2(1.00, 1.25, 1.50, 1.75); }
void main() {  for (int i = 0; i < 3; i++) { f(); w += vec3((z[0] + z[1]).xy, z[1].y); } gl_FragColor = vec4(vec3((z[0] + z[1]).xy, z[1].y) + w, 1.0); }
