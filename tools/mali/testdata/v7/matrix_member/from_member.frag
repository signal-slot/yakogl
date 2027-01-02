precision highp float; varying highp vec4 vh; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat2 b; float k; };
void main() { T z; z.b = m2; z.b[0] = vh.xy; z.k = vh.z; mat2 q = z.b; q[1] = vh.zw; gl_FragColor = vec4(vec3(q * vh.xy, z.k), 1.0); }
