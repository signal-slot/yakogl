precision mediump float;
varying vec4 x;
void main(void)
{
    const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0);
    vec3 v = x.xyz;
    vec3 i = floor(v + dot(v, C.yyy));
    vec3 x0 = v - i + dot(i, C.xxx);
    vec3 x1 = x0 + 1.0 * C.xxx;
    vec3 x2 = x0 + 2.0 * C.xxx;
    vec3 x3 = x0 - 1. + 3.0 * C.xxx;
    gl_FragColor = vec4(x1 * x2 + x3, x.w);
}
