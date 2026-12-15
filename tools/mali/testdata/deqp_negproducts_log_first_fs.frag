precision mediump float;
varying mediump float e;
varying mediump float j;
void main()
{
gl_FragColor = vec4(-2.0 * log(e));
}
