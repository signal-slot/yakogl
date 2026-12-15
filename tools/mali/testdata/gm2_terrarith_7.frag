precision mediump float;
varying vec4 x;
void main(void)
{
    float s = 0.0;
    s += abs(x.x * x.y - 1.0);
    s += 0.5 * abs(x.y * x.y - 0.75);
    gl_FragColor = vec4(s);
}
