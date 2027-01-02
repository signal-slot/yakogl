precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
vec3 f(T z) { return z.b[1] + z.b[2] * z.o; }
void main() { T z; z.b = m; z.b[1] = vh.xyz; z.o = vh.yzw; gl_FragColor = vec4(f(z), 1.0); }
