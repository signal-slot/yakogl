precision mediump float;
varying vec4 x;
vec4 permute(highp vec4 x)
{
    return mod(((x * 34.0) + 1.0) * x, 289.0);
}
void main(void)
{
    gl_FragColor = permute(x);
}
