varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two;

void main()
{
    mediump vec4 coords = v_coords;
    mediump mat3 tmp;
    tmp[ui_zero]  = vec3(coords);
    tmp[ui_one]   = vec3(coords.yzwx) * 0.5;
    tmp[ui_two]   = vec3(coords.zwxy) * 0.25;
    mediump vec3 res = vec3(0.0);
    res += tmp[ui_zero];
    res += tmp[ui_one];
    res += tmp[ui_two];
    gl_FragColor = vec4(res, 1.0);
}
