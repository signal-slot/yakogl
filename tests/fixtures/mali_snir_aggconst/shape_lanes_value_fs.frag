precision highp float;
varying highp vec4 v_c;
void main()
{
    vec4 t = v_c;
    float r = (t.yz += v_c.xw).y * 2.0;
    gl_FragColor = t * r;
}
