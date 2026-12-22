precision mediump float;
varying vec4 x;
void main(void)
{
    const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0);
    gl_FragColor = vec4(x.xy * C, x.zw);
}
