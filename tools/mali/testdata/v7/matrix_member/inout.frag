precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
void f(inout T z) { z.b[1] = z.b[0] + vh.xyz; }
void main() { T z; z.b = m; z.o = vh.yzw; f(z); gl_FragColor = vec4(z.b[0] + z.b[1] + z.o, 1.0); }
