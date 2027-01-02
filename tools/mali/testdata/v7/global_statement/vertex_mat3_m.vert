precision mediump float; attribute highp vec4 a; attribute highp vec4 b; varying highp vec4 vo; highp vec4 vi; uniform highp vec4 uh; uniform bool q; uniform int n;
mat3 z;
vec3 k; vec3 r[2];
void f() { r[1] = vi.xyz * 3.0; k = vi.yzx + 0.75; z = mat3(1.00, 1.25, 1.50, 1.75, 2.00, 2.25, 2.50, 2.75, 3.00); k = k * 1.25 + r[1]; }
void main() { vi = b;  f(); vo = vec4(vec3((z[0] + z[1]).xy, z[2].y) + k, 1.0); gl_Position = b; }
