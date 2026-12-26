precision mediump float;
struct S { float v; sampler2D t[2]; };
uniform S u[3];
void main (void) {
    vec4 r = texture2D(u[0].t[0], vec2(0.0));
    r *= texture2D(u[0].t[1], vec2(0.0));
    r *= texture2D(u[1].t[0], vec2(0.0));
    r *= texture2D(u[1].t[1], vec2(0.0));
    gl_FragColor = r * u[1].v;
}
