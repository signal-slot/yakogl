precision mediump float;
varying vec4 x;
void main(void)
{
    vec4 j = x * 3.0;
    vec4 a = floor(j * 0.25);
    vec4 b = floor(j - 4.0 * a);
    gl_FragColor = 1.0 - abs(a * 0.5 + 0.25) - abs(b * 0.5 + 0.25);
}
