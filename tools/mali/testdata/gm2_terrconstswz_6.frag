precision mediump float;
varying vec3 w;
void main()
{
    gl_FragColor = vec4(w, 1.0);
}
