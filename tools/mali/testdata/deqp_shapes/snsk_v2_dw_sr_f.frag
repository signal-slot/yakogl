varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one;

void main()
{
    mediump vec2 coords = vec2(v_coords);
    mediump vec2 tmp;
    tmp[ui_zero]  = coords.x;
    tmp[ui_one]   = coords.y * 0.5;
    mediump float res = 0.0;
    res += tmp[0];
    res += tmp[1];
    gl_FragColor = vec4(vec3(res), 1.0);
}
