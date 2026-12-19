precision highp float;
varying vec4 x;
void main(void)
{
    vec4 p = x * x.yzwx;
    vec4 t0 = x * 2.0 + p;
    vec4 t1 = x * 3.0 + p;
    vec4 t2 = x * 4.0 + p;
    vec4 t3 = x * 5.0 + p;
    vec4 t4 = x * 6.0 + p;
    vec4 t5 = x * 7.0 + p;
    vec4 t6 = x * 8.0 + p;
    vec4 t7 = x * 9.0 + p;
    vec4 t8 = x * 10.0 + p;
    vec4 t9 = x * 11.0 + p;
    vec4 s = t0 + t1 + t2 + t3 + t4 + t5 + t6 + t7 + t8 + t9;
    gl_FragColor = t0 * (s + 2.0) + t1 * (s + 3.0) + t2 * (s + 4.0) + t3 * (s + 5.0) + t4 * (s + 6.0) + t5 * (s + 7.0) + t6 * (s + 8.0) + t7 * (s + 9.0) + t8 * (s + 10.0) + t9 * (s + 11.0);
}
