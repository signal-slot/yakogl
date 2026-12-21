precision mediump float;
uniform mediump mat3 u_m;
varying mediump float v;
mediump float cmp3(mediump vec3 a, mediump vec3 b) { return (a.x - b.x) * (a.y - b.y) * (a.z - b.z); }
mediump float cmpm(mediump mat3 a, mediump mat3 b) { return cmp3(a[0], b[0]) * cmp3(a[1], b[1]) * cmp3(a[2], b[2]); }
void main()
{
    mediump float r = v;
    r *= cmpm(u_m, mat3(-3.14, 0.67, -5.81, -9.53, -4.10, -8.75, -4.65, -7.61, 8.10));
    gl_FragColor = vec4(r, r, r, 1.0);
}
