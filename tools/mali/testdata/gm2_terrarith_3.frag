precision mediump float;
varying vec4 x;
vec4 wrap(highp vec4 s)
{
    return mod((s * 13.0 + 1.0) * s, 97.0);
}
void main(void)
{
    gl_FragColor = wrap(x);
}
