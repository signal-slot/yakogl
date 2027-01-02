precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; }; struct O { vec3 s; T t; };
void main() { O x; x.t.b = m; x.t.b[1] = vh.xyz; x.t.o = vh.yzw; x.s = vh.xyz; T y = x.t; gl_FragColor = vec4(y.b[1] + y.b[0] * y.o + x.s, 1.0); }
