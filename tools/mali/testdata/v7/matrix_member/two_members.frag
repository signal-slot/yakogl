precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat3 b; mat3 c; };
void main() { T z; z.b = m; z.c = z.b; z.c[0] = vh.xyz; gl_FragColor = vec4(z.b[0] + z.c[0] + z.c[2], 1.0); }
