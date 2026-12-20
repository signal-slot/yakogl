precision mediump float;
varying vec4 x;
void main(void)
{
    float s = step(x.x, x.y);
    gl_FragColor = step(0.5, x * 2.0 - x.yzwx) + s;
}
