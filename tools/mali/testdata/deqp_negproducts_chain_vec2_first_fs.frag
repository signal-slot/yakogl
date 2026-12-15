precision mediump float;
varying vec2 a2;
uniform vec2 u;
void main()
{
gl_FragColor = vec4(-3.0 * (a2 * u), 0.0, 1.0);
}
