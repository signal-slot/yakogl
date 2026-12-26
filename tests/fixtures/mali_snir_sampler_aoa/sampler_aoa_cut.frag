precision mediump float;
struct I { samplerCube c; };
struct O { I i[2]; };
struct A { sampler2D t[2]; };
uniform O u_o[2];
uniform A u_a[2];
void main (void) {
    vec4 r = textureCube(u_o[0].i[0].c, vec3(0.0));
    r *= textureCube(u_o[0].i[1].c, vec3(0.0));
    r *= textureCube(u_o[1].i[0].c, vec3(0.0));
    r *= textureCube(u_o[1].i[1].c, vec3(0.0));
    r *= texture2D(u_a[0].t[0], vec2(0.0));
    r *= texture2D(u_a[0].t[1], vec2(0.0));
    r *= texture2D(u_a[1].t[0], vec2(0.0));
    r *= texture2D(u_a[1].t[1], vec2(0.0));
    gl_FragColor = r;
}
