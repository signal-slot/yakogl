precision mediump float;
varying vec4 x;
vec4 wrap(highp vec4 s)
{
    return mod((s * 13.0 + 1.0) * s, 97.0);
}
void main(void)
{
    vec4 c = x.yxwz * 3.0 + vec4(0.0, 0.5, 0.25, 1.0);
    gl_FragColor = wrap(wrap(c) + x.x);
}
