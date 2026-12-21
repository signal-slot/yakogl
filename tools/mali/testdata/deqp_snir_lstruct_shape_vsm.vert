attribute highp vec4 a_position;
uniform mediump mat3 u_m;
varying mediump float v;
mediump float cmp3(mediump vec3 a, mediump vec3 b) { return (a.x - b.x) * (a.y - b.y) * (a.z - b.z); }
mediump float cmpm(mediump mat3 a, mediump mat3 b) { return cmp3(a[0], b[0]) * cmp3(a[1], b[1]) * cmp3(a[2], b[2]); }
void main()
{
    gl_Position = a_position;
    mediump float r = a_position.x;
    r *= cmpm(u_m, mat3(9.28, -5.20, 6.59, 8.21, -8.27, -4.96, -2.05, -6.05, 4.92));
    v = r;
}
