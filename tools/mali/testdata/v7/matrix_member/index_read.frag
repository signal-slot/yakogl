precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
void main() { T z; z.b = m; z.o = vh.xyz; gl_FragColor = vec4(z.b[n] + z.o, 1.0); }
