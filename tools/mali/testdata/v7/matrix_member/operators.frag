precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat2 b; float k; };
void main() { T z; z.b = m2; z.b += m2; z.b = z.b * vh.y; z.k = vh.x; gl_FragColor = vec4(vec3(z.b[0] + z.b[1], z.k), 1.0); }
