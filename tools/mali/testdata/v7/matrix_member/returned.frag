precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
T f() { T z; z.b = m; z.b[1] = vh.xyz; z.o = vh.yzw; return z; }
void main() { T z = f(); gl_FragColor = vec4(z.b[1] + z.b[2] * z.o, 1.0); }
